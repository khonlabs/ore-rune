//! A change to a whole series, planned with its instances changed or deleted on their own in mind.
//! Where the series' events move, its service lets go of what was changed on its own, a deletion
//! too; so the plan is how the series is to stand, those instances with it ([`wanted`]), and the
//! changes that bring it there ([`steps`]): the series' own first, then those its service won't
//! have made by it. The same steps the other way take the change back.

use std::sync::Arc;

use jiff::tz::TimeZone;

use super::families::Families;
use super::overlay::{self, series_time};
use crate::change::EventChanges;
use crate::event::{Event, EventId, Series, Status};
use crate::intent::series_changes;
use crate::recurrence::SeriesMove;
use crate::request::Work;
use crate::time::{EventTime, InstanceStart};

/// The occurrence of a series the person changed: where the series puts it, and when it happened.
pub(super) struct Edited<'a> {
    pub instance: Option<InstanceStart>,
    pub time: &'a EventTime,
}

/// The family of `series` as `changes`, made to all its events from its occurrence `edited`, is to
/// leave it, and the id its occurrence edited then has, while it makes it. An instance changed or
/// deleted on its own stays so, where the series' events went; and the one edited is as the person
/// left it, whatever was its own.
pub(super) fn wanted(
    family: &Families,
    series: &Event,
    edited: &Edited<'_>,
    changes: &EventChanges,
    zone_of: &dyn Fn(&Event) -> TimeZone,
) -> (Families, Option<EventId>) {
    let zone = zone_of(series);
    let mut after = series_changes(series, edited.time, changes.clone(), &zone).applied_to(series);
    let after_zone = zone_of(&after);
    if after.time != series.time || after.series != series.series {
        after = after.counting_in(&after_zone);
    }
    let is_edited = |start: InstanceStart| edited.instance == Some(start);
    let by = match (&changes.time, &series.series) {
        (Some(moved), Series::Recurring(before)) => {
            Some(SeriesMove::new(&series.time, before, edited.time, moved, &zone))
        }
        _ => None,
    };
    let put_at = changes.time.as_ref().unwrap_or(edited.time).instance_start();
    // One moved on its own before is the one a repeat chosen for it makes there, not a second.
    let is_chosen_for_it = changes.recurrence.is_some() && after.makes(put_at, &after_zone);
    let place = |start: InstanceStart| match &by {
        _ if is_chosen_for_it && is_edited(start) => put_at,
        Some(by) => by.place(start),
        None => start,
    };
    let now_at = edited.instance.map_or(put_at, place);
    let edited_id = after.occurrence_at(now_at, &after_zone);
    let whole = series.id();
    let own = family.family(&whole).filter_map(|row| Some((row, row.series.instance_start()?)));
    // Where two would go to one place, the one edited has it, then one that stays.
    let placed = own.map(|(row, from)| (row, from, place(from)));
    let mut placed: Vec<_> = placed.filter(|&(_, from, to)| is_edited(from) || to != now_at).collect();
    placed.sort_by_key(|&(_, from, to)| from != to);
    let mut wanted = Families::default();
    for (row, from, to) in placed.into_iter().filter(|&(_, _, to)| after.makes(to, &after_zone)) {
        let time = match &changes.time {
            Some(moved) if is_edited(from) => moved.clone(),
            _ => series_time(row, series, &after, from, to, &after_zone),
        };
        let mut row = Event { time, ..changes.applied_to(row) };
        if from != to {
            // Its service has another id for the instance there.
            row = row.unnamed();
        }
        row.series = Series::Instance { series: series.remote.clone(), start: to };
        if wanted.get(&row.id()).is_none() {
            wanted.insert(Arc::new(row));
        }
    }
    wanted.insert(Arc::new(after));
    (wanted, edited_id)
}

/// The changes that take the family `whole` from where `from` has it to where `to` does, as its
/// service makes each. A deletion the service would let go of is kept by the series leaving the
/// instance out.
pub(super) fn steps(
    whole: &EventId,
    from: &Families,
    to: &Families,
    zone_of: &dyn Fn(&Event) -> TimeZone,
) -> Vec<Work> {
    let (Some(before), Some(after)) = (from.get(whole), to.get(whole)) else { return Vec::new() };
    let mut plain = from.clone();
    overlay::apply(&update(whole, EventChanges::between(before, after)), &mut plain, zone_of);
    let back = |id: &EventId| plain.get(id).is_none_or(|row| row.status != Status::Cancelled);
    let after = leaving_out_deleted(after, to, back, zone_of);

    let mut reached = from.clone();
    let mut steps = Vec::new();
    let mut take = |step: Work, reached: &mut Families| {
        overlay::apply(&step, reached, zone_of);
        steps.push(step);
    };
    let own = EventChanges::between(before, &after);
    if !own.is_empty() {
        take(update(whole, own), &mut reached);
    }
    let zone = zone_of(&after);
    let made = |id: &EventId| {
        let start = id.instance.filter(|start| after.makes(*start, &zone))?;
        Some(Arc::new(after.instance_row(start, &zone)))
    };
    // Those `to` has as the series makes them, after those it has as they are on their own.
    let ids = |family: &Families| -> Vec<EventId> { family.family(whole).map(|row| row.id()).collect() };
    let left: Vec<EventId> = ids(&reached).into_iter().filter(|id| to.get(id).is_none()).collect();
    for id in ids(to).into_iter().chain(left).filter(|id| id.instance.is_some()) {
        let as_made = made(&id);
        let Some(wanted) = to.get(&id).or(as_made.as_ref()).filter(|row| row.status != Status::Cancelled) else {
            continue;
        };
        if let Some(deleted) = reached.get(&id).filter(|row| row.status == Status::Cancelled)
            && let Some(as_made) = &as_made
        {
            let back = Event { remote: deleted.remote.clone(), ..(**as_made).clone() };
            take(Work::Restore(back), &mut reached);
        }
        let Some(now) = reached.get(&id).or(as_made.as_ref()) else { continue };
        let own = EventChanges::between(now, wanted);
        if !own.is_empty() {
            take(update(&id, own), &mut reached);
        }
    }
    steps
}

/// `series` leaving out the instances `family` has deleted on their own that `back` says would
/// come back.
pub(super) fn leaving_out_deleted(
    series: &Event,
    family: &Families,
    back: impl Fn(&EventId) -> bool,
    zone_of: &dyn Fn(&Event) -> TimeZone,
) -> Event {
    let zone = zone_of(series);
    let deleted: Vec<String> = family
        .family(&series.id())
        .filter(|row| row.status == Status::Cancelled && back(&row.id()))
        .filter_map(|row| row.series.instance_start())
        .filter(|start| series.makes(*start, &zone))
        .map(|start| start.key())
        .collect();
    let mut left = series.clone();
    if let Series::Recurring(recurrence) = &mut left.series
        && !deleted.is_empty()
    {
        let kind = if series.time.is_all_day() { ";VALUE=DATE" } else { "" };
        recurrence.lines.push(format!("EXDATE{kind}:{}", deleted.join(",")));
    }
    left
}

/// The family of `carried`, the series that carries `series` on from its instance at `at`: what was
/// changed or deleted on its own from there on is so in it too.
pub(super) fn carried_on(
    family: &Families,
    series: &Event,
    at: InstanceStart,
    carried: &Event,
    zone: &TimeZone,
) -> Families {
    let mut rows = Families::default();
    for row in family.family(&series.id()) {
        let Some(start) = row.series.instance_start().filter(|start| *start >= at) else { continue };
        let own = EventChanges::between(&series.instance_row(start, zone), row);
        let row = Event { status: row.status, ..own.applied_to(&carried.instance_row(start, zone)) };
        rows.insert(Arc::new(row));
    }
    rows.insert(Arc::new(carried.clone()));
    rows
}

fn update(target: &EventId, changes: EventChanges) -> Work {
    Work::Update { target: target.clone(), changes }
}

#[cfg(test)]
mod tests;
