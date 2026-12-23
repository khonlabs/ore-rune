//! How each change on its way shows: made over the families it changes, as they stand before it.
//! The same change made over a newer copy from the service shows over that one, so the store can
//! make every change again whenever a copy beneath it changes.
//!
//! A change to a whole series reaches its instances changed on their own as Google Calendar has it:
//! one the series still puts where it did takes the change over what it says itself, and one it no
//! longer does goes, the mark of an instance deleted among them.

use std::sync::Arc;

use jiff::tz::TimeZone;

use super::families::Families;
use crate::calendar::Calendar;
use crate::change::EventChanges;
use crate::event::{Event, EventId, Series, Status};
use crate::request::Work;
use crate::time::{EventTime, InstanceStart};

/// The events `work` changes, `rows`, as it makes them: what a calendar service that keeps `rows` has
/// once it did it, each family's in order. One deleted is among them, cancelled; one no longer
/// there isn't. `zone_of` gives the zone a series counts its instances in.
pub fn made_over(
    work: &Work,
    rows: impl IntoIterator<Item = Arc<Event>>,
    zone_of: &dyn Fn(&Event) -> TimeZone,
) -> Vec<Arc<Event>> {
    let mut families = Families::default();
    for row in rows {
        families.insert(row);
    }
    apply(work, &mut families, zone_of);
    work.events().flat_map(|whole| families.family(&whole).cloned().collect::<Vec<_>>()).collect()
}

/// Makes `work` over `rows`. `zone_of` gives the zone a series counts its instances in.
pub(super) fn apply(work: &Work, rows: &mut Families, zone_of: &dyn Fn(&Event) -> TimeZone) {
    match work {
        Work::Create(event) => {
            if rows.get(&event.id()).is_none() {
                rows.insert(Arc::new(event.clone()));
            }
        }
        Work::Update { target, changes } if target.instance.is_none() => change_whole(rows, target, changes, zone_of),
        Work::Update { target, changes } => change(rows, target, zone_of, |row| changes.applied_to(row)),
        Work::Delete { target } if target.instance.is_none() => delete_whole(rows, target),
        Work::Delete { target } => {
            change(rows, target, zone_of, |row| Event { status: Status::Cancelled, ..row.clone() });
        }
        Work::Respond { target, response, comment } if target.instance.is_none() => {
            // An answer to a series answers each instance still on.
            let family: Vec<Arc<Event>> = rows.family(target).cloned().collect();
            for row in family.iter().filter(|row| row.status != Status::Cancelled) {
                rows.insert(Arc::new(row.responding(*response, comment.clone())));
            }
        }
        Work::Respond { target, response, comment } => {
            change(rows, target, zone_of, |row| row.responding(*response, comment.clone()));
        }
        Work::Move { event, to } => {
            for row in rows.take_family(event) {
                let row = Event { calendar: *to, ..(*row).clone() };
                // Its service has yet to say which instances of a series it still has there.
                let is_instance = row.series.instance_start().is_some();
                rows.insert(Arc::new(if is_instance { row.unnamed() } else { row }));
            }
        }
        Work::Split { series, at, following } => {
            end_before(rows, series, *at, zone_of);
            if let Some(following) = following
                && rows.get(&following.id()).is_none()
            {
                rows.insert(Arc::new(following.clone()));
            }
        }
        Work::Restore(event) => {
            rows.insert(Arc::new(event.clone()));
        }
        // What shows of a calendar, and whether it does at all, is the store's to say.
        Work::ChangeCalendar { .. } | Work::Unsubscribe { .. } => {}
    }
}

/// Whether what `work` changes is still there among `rows`, not deleted; what it makes, or brings
/// back whole, needn't be. `zone_of` gives the zone a series counts its instances in.
pub(super) fn finds(work: &Work, rows: &Families, zone_of: &dyn Fn(&Event) -> TimeZone) -> bool {
    let target = match work {
        Work::Update { target, .. } | Work::Delete { target } | Work::Respond { target, .. } => target.clone(),
        Work::Move { event, .. } => event.clone(),
        Work::Split { series, .. } => series.clone(),
        // An instance comes back to its series.
        Work::Restore(event) if event.series.instance_start().is_some() => event.id().whole(),
        Work::Create(_) | Work::Restore(_) | Work::ChangeCalendar { .. } | Work::Unsubscribe { .. } => return true,
    };
    match (rows.get(&target), target.instance) {
        (Some(row), _) => row.status != Status::Cancelled,
        (None, Some(start)) => rows.get(&target.whole()).is_some_and(|series| series.makes(start, &zone_of(series))),
        (None, None) => false,
    }
}

/// Makes `work` over `calendar`, when it is a change to it.
pub(super) fn apply_to_calendar(work: &Work, calendar: &mut Calendar) {
    if let Work::ChangeCalendar { calendar: id, change } = work
        && *id == calendar.id
    {
        *calendar = change.applied_to(calendar);
    }
}

/// Deletes the single event or the series `target` names, a series with every instance of it.
fn delete_whole(rows: &mut Families, target: &EventId) {
    let family: Vec<Arc<Event>> = rows.family(target).cloned().collect();
    for row in family {
        rows.insert(Arc::new(Event { status: Status::Cancelled, ..(*row).clone() }));
    }
}

/// Ends the series `target` before the instance the person found at `at`, those from there on
/// changed on their own going with the rest. Moved since on another device, it ends before the
/// instance it has that day now, and is deleted when it has none sooner.
fn end_before(rows: &mut Families, target: &EventId, at: InstanceStart, zone_of: &dyn Fn(&Event) -> TimeZone) {
    let Some(master) = rows.get(target).cloned() else { return };
    let Series::Recurring(recurrence) = &master.series else { return };
    let (first, zone) = (master.time.instance_start(), zone_of(&master));
    let at = master.found_at(at, &zone);
    if at <= first {
        return delete_whole(rows, target);
    }
    if let Some((ending, _)) = recurrence.split(at, first, &zone) {
        rows.insert(Arc::new(Event { series: Series::Recurring(ending), ..(*master).clone() }));
    }
    let later = rows.family(target).filter(|row| row.series.instance_start().is_some_and(|start| start >= at));
    let later: Vec<EventId> = later.map(|row| row.id()).collect();
    for id in later {
        rows.remove(&id);
    }
}

/// Changes the single event or the series `target` names, and with a series its instances changed on
/// their own: those it still makes take the change, the others go.
fn change_whole(rows: &mut Families, target: &EventId, changes: &EventChanges, zone_of: &dyn Fn(&Event) -> TimeZone) {
    let Some(before) = rows.get(target).cloned() else { return };
    let after = changes.applied_to(&before);
    let zone = zone_of(&after);
    let instances: Vec<Arc<Event>> =
        rows.family(target).filter(|row| row.series.instance_start().is_some()).cloned().collect();
    for row in instances {
        let Some(start) = row.series.instance_start() else { continue };
        if !after.makes(start, &zone) {
            rows.remove(&row.id());
        } else if row.status != Status::Cancelled {
            let time = series_time(&row, &before, &after, start, start, &zone);
            rows.insert(Arc::new(Event { time, ..changes.applied_to(&row) }));
        }
    }
    rows.insert(Arc::new(after));
}

/// When the instance `row`, which the series put at `from`, happens once the series `before` is
/// `after` and puts it at `to`: where the series puts it, or, moved by hand, where it was, as long
/// as the series' events now are when that changed.
pub(super) fn series_time(
    row: &Event,
    before: &Event,
    after: &Event,
    from: InstanceStart,
    to: InstanceStart,
    zone: &TimeZone,
) -> EventTime {
    let is = after.time.moved_to(to, zone);
    if row.time == before.time.moved_to(from, zone) {
        return is;
    }
    let same_kind = row.time.is_all_day() == is.is_all_day();
    // Told on one day, since a day is not as long as another where the clocks change.
    let lengthened = before.time.moved_to(to, zone).window(zone).duration() != is.window(zone).duration();
    if same_kind && lengthened { is.moved_to(row.time.instance_start(), zone) } else { row.time.clone() }
}

/// Changes the row `target` names. An instance its series makes, which has no row of its own yet,
/// gets one: the series' copy, placed where the series puts it.
fn change(rows: &mut Families, target: &EventId, zone_of: &dyn Fn(&Event) -> TimeZone, how: impl Fn(&Event) -> Event) {
    let row = match (rows.get(target), target.instance) {
        (Some(row), _) => row.clone(),
        (None, Some(start)) => {
            let Some(series) = rows.get(&target.whole()) else { return };
            let zone = zone_of(series);
            if !series.makes(start, &zone) {
                return;
            }
            Arc::new(series.instance_row(start, &zone))
        }
        (None, None) => return,
    };
    rows.insert(Arc::new(how(&row)));
}
