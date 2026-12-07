//! How each change on its way shows: made over the families it changes, as they stand before it.
//! The same change made over a newer copy from the service shows over that one, so the store can
//! make every change again whenever a copy beneath it changes.

use std::sync::Arc;

use jiff::tz::TimeZone;

use super::families::Families;
use crate::calendar::Calendar;
use crate::event::{Event, EventId, Series, Status};
use crate::request::Work;

/// Makes `work` over `rows`. `zone_of` gives the zone a series counts its instances in.
pub(super) fn apply(work: &Work, rows: &mut Families, zone_of: &dyn Fn(&Event) -> TimeZone) {
    match work {
        Work::Create(event) => {
            if rows.get(&event.id()).is_none() {
                rows.insert(Arc::new(event.clone()));
            }
        }
        Work::Update { target, changes } => change(rows, target, zone_of, |row| changes.applied_to(row)),
        Work::Delete { target } if target.instance.is_none() => {
            // A series deleted takes every instance with it.
            let family: Vec<Arc<Event>> = rows.family(target).cloned().collect();
            for row in family {
                rows.insert(Arc::new(Event { status: Status::Cancelled, ..(*row).clone() }));
            }
        }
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
                rows.insert(Arc::new(Event { calendar: *to, ..(*row).clone() }));
            }
        }
        Work::Split { series, at, following } => {
            if let Some(master) = rows.get(series).cloned()
                && let Series::Recurring(recurrence) = &master.series
                && let Some((ending, _)) = recurrence.split(*at, master.time.instance_start(), &zone_of(&master))
            {
                rows.insert(Arc::new(Event { series: Series::Recurring(ending), ..(*master).clone() }));
            }
            let following_instances: Vec<Arc<Event>> = rows
                .family(series)
                .filter(|row| row.series.instance_start().is_some_and(|start| start >= *at))
                .cloned()
                .collect();
            for row in following_instances {
                rows.insert(Arc::new(Event { status: Status::Cancelled, ..(*row).clone() }));
            }
            if let Some(following) = following
                && rows.get(&following.id()).is_none()
            {
                rows.insert(Arc::new(following.clone()));
            }
        }
        Work::Restore(event) => {
            rows.insert(Arc::new(Event { status: Status::Confirmed, ..event.clone() }));
        }
        // What shows of a calendar, and whether it does at all, is the store's to say.
        Work::ChangeCalendar { .. } | Work::Unsubscribe { .. } => {}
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

/// Changes the row `target` names. An instance its series makes, which has no row of its own yet,
/// gets one: the series' copy, placed where the series puts it.
fn change(rows: &mut Families, target: &EventId, zone_of: &dyn Fn(&Event) -> TimeZone, how: impl Fn(&Event) -> Event) {
    let row = match (rows.get(target), target.instance) {
        (Some(row), _) => row.clone(),
        (None, Some(start)) => match rows.get(&target.whole()) {
            Some(series) if matches!(series.series, Series::Recurring(_)) => {
                Arc::new(series.instance_row(start, &zone_of(series)))
            }
            _ => return,
        },
        (None, None) => return,
    };
    rows.insert(Arc::new(how(&row)));
}
