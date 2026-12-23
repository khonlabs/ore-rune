//! Changes made here, carried out on Google Calendar, one call at a time: what Google Calendar gave
//! back takes the place of the copies here.
//!
//! An edit names only the fields it changes, so a field changed elsewhere meanwhile keeps that
//! change; the guest list, which Google Calendar keeps whole, is changed over its latest version
//! and written only if nobody changed the event since. An answer to an invitation is written as
//! the calendar's own guest's alone. An instance of a series that has no id here yet is looked up
//! by where its series puts it.
//!
//! A call whose answer was lost may have been done. Asked again, an edit, a deletion or an answer
//! does no more than it did; making an event looks first for the one an earlier try made, under
//! Ore's id for it, and moving one finds it where it was going, there being nothing to move any more.
//!
//! An event is gone only when Google Calendar says so of the event itself: it goes from here too, so
//! a calendar gone, or one the account may no longer change, refuses the change instead.

use ore_calendar::change::EventChanges;
use ore_calendar::request::{Answer, Work};
use ore_calendar::store::Call;
use ore_calendar::{CalendarId, Event, EventId, InstanceStart, Series, Status};
use ore_core::ServerError;

use super::api::{Api, Reply, Telling};
use super::body;
use super::mapping::{self, Mapped};
use super::resources;
use crate::calendar::CallError;

/// How many times a change to the guest list is made again over a newer version when someone
/// changes the event meanwhile, before it waits for a later try.
const MOST_RACES: usize = 3;

/// Why an event can't go on a calendar Google Calendar doesn't have.
const NO_CALENDAR: &str = "Google Calendar no longer has the calendar the event was to be on.";

/// Carries out `call` on Google Calendar: its copies of what the call changed.
pub(super) fn perform(api: &Api, call: &Call) -> Result<Answer, CallError> {
    let id = call.work.calendar();
    let calendar = remote_calendar(call, id).ok_or(CallError::Gone)?;
    let telling = Telling::guests(call.notify);
    match &call.work {
        Work::Create(event) => answer(id, vec![make(api, calendar, event, call)?], Vec::new()),
        Work::Update { target, changes } => update(api, call, calendar, target, changes),
        Work::Delete { target } => {
            let event = remote_id(api, calendar, target, row(call, target))?;
            match api.delete(calendar, &event, telling)? {
                Reply::Done(()) => Ok(Answer::default()),
                Reply::Gone => Err(CallError::Gone),
                Reply::Conflict => Err(conflict()),
            }
        }
        Work::Respond { target, response, comment } => {
            let row = row(call, target).ok_or(CallError::Gone)?;
            let event = remote_id(api, calendar, target, Some(row))?;
            let guest = row.self_attendee().ok_or_else(|| {
                refused("Ore can’t tell which of the event’s guests this calendar is, so it can’t answer for it.")
            })?;
            let body = body::response(&guest.email, *response, comment.as_deref());
            // An organizer whose calendar isn't Google's hears the answer by email or not at all.
            let answered = changed(api.patch(calendar, &event, &body, Telling::Outsiders, None)?)?;
            answer(id, vec![answered], Vec::new())
        }
        Work::Move { event, to } => {
            let destination = remote_calendar(call, *to).ok_or_else(|| refused(NO_CALENDAR))?;
            let moved = move_to(api, calendar, &event.event, destination, telling)?;
            answer(*to, vec![moved], vec![event.whole()])
        }
        Work::Split { series, at, following } => split(api, call, calendar, series, *at, following.as_ref()),
        Work::Restore(event) => {
            let target = event.id();
            let remote = remote_id(api, calendar, &target, Some(event))?;
            match api.patch(calendar, &remote, &body::restored(event), telling, None)? {
                Reply::Done(restored) if is_cancelled(&restored) => {
                    Err(refused("Google Calendar wouldn’t put the event back."))
                }
                // Deleted before Google Calendar ever heard of it, or so long ago that it kept no copy.
                Reply::Gone if target.instance.is_none() => {
                    answer(id, vec![make(api, calendar, event, call)?], Vec::new())
                }
                reply => answer(id, vec![changed(reply)?], Vec::new()),
            }
        }
        Work::ChangeCalendar { change, .. } => match api.patch_calendar(calendar, &body::calendar_change(change))? {
            Reply::Done(entry) => {
                Ok(Answer { calendar: Some(Box::new(mapping::calendar(entry))), ..Answer::default() })
            }
            Reply::Gone => Err(CallError::Gone),
            Reply::Conflict => Err(conflict()),
        },
        Work::Unsubscribe { .. } => match api.unsubscribe(calendar)? {
            Reply::Done(()) => Ok(Answer::default()),
            Reply::Gone => Err(CallError::Gone),
            Reply::Conflict => Err(conflict()),
        },
    }
}

/// Google Calendar's id for calendar `id`, which the call names; none for one gone from the list
/// meanwhile.
fn remote_calendar(call: &Call, id: CalendarId) -> Option<&str> {
    call.calendars.get(&id).map(String::as_str)
}

/// The row `target` names, as the call makes it.
fn row<'a>(call: &'a Call, target: &EventId) -> Option<&'a Event> {
    call.rows.iter().map(AsRef::as_ref).find(|row| row.id() == *target)
}

/// Google Calendar's id for the event or instance `target`: `row`'s, when it has one; else, for an
/// instance its series makes, the one Google Calendar has for it. Gone when it has none.
fn remote_id(api: &Api, calendar: &str, target: &EventId, row: Option<&Event>) -> Result<String, CallError> {
    if let Some(remote) = row.map(|row| row.remote.as_str()).filter(|remote| !remote.is_empty()) {
        return Ok(remote.to_owned());
    }
    match target.instance {
        None => Ok(target.event.clone()),
        Some(start) => api.instance(calendar, &target.event, start)?.map(|instance| instance.id).ok_or(CallError::Gone),
    }
}

/// Makes `event` on `calendar` under Ore's id for it, once: when an earlier try may have made it,
/// the one it made.
fn make(api: &Api, calendar: &str, event: &Event, call: &Call) -> Result<resources::Event, CallError> {
    if call.reached
        && let Some(made) = made(api, calendar, &event.remote)?
    {
        return Ok(made);
    }
    match api.insert(calendar, &body::event(event), Telling::guests(call.notify))? {
        Reply::Done(made) => Ok(made),
        // Taken by the try whose answer was lost: Ore's ids are its own.
        Reply::Conflict => made(api, calendar, &event.remote)?.ok_or(CallError::Gone),
        Reply::Gone => Err(refused(NO_CALENDAR)),
    }
}

/// The event made under `id` on `calendar`, when there is one. One made and since deleted
/// elsewhere is gone.
fn made(api: &Api, calendar: &str, id: &str) -> Result<Option<resources::Event>, CallError> {
    match api.event(calendar, id)? {
        Reply::Done(event) if is_cancelled(&event) => Err(CallError::Gone),
        Reply::Done(event) => Ok(Some(event)),
        Reply::Gone | Reply::Conflict => Ok(None),
    }
}

/// Moves the event `id` from `calendar` to `destination`: as it is there. When Google Calendar won't,
/// an earlier try whose answer was lost may have moved it already; the copy an invitation puts on a
/// calendar, someone else's event, isn't one moved there.
fn move_to(
    api: &Api,
    calendar: &str,
    id: &str,
    destination: &str,
    telling: Telling,
) -> Result<resources::Event, CallError> {
    let error = match api.move_to(calendar, id, destination, telling) {
        Ok(Reply::Done(moved)) => return Ok(moved),
        Ok(Reply::Conflict) => return Err(conflict()),
        Ok(Reply::Gone) => None,
        Err(ServerError::Refused(why)) => Some(refused(&why)),
        Err(error) => return Err(error.into()),
    };
    if let Reply::Done(event) = api.event(destination, id)?
        && !is_cancelled(&event)
        && event.organizer.as_ref().is_some_and(|organizer| organizer.is_self)
    {
        return Ok(event);
    }
    match error {
        Some(error) => Err(error),
        // Still where it was: it is the calendar it was to go to that isn't there.
        None if made(api, calendar, id)?.is_some() => Err(refused(NO_CALENDAR)),
        None => Err(CallError::Gone),
    }
}

/// Edits the event or instance `target` by `changes`. A change to the guest list is made over the
/// latest list, and written only if the event stayed as it was read.
fn update(
    api: &Api,
    call: &Call,
    calendar: &str,
    target: &EventId,
    changes: &EventChanges,
) -> Result<Answer, CallError> {
    let event = remote_id(api, calendar, target, row(call, target))?;
    let instance = target.instance.is_some();
    let telling = Telling::guests(call.notify);
    let Some(guests) = &changes.guests else {
        let body = body::changes(changes, None, instance);
        let edited = changed(api.patch(calendar, &event, &body, telling, None)?)?;
        return answer(target.calendar, vec![edited], Vec::new());
    };
    for _ in 0..MOST_RACES {
        let Some(latest) = made(api, calendar, &event)? else { return Err(CallError::Gone) };
        let Mapped::Event(latest) = mapping::event(target.calendar, latest)? else { return Err(CallError::Gone) };
        if latest.attendees_omitted {
            return Err(refused("Google Calendar didn’t give the event’s whole guest list, so Ore can’t change it."));
        }
        let body = body::changes(changes, Some(&guests.applied_to(&latest.attendees)), instance);
        match api.patch(calendar, &event, &body, telling, latest.etag.as_deref())? {
            Reply::Conflict => continue,
            reply => return answer(target.calendar, vec![changed(reply)?], Vec::new()),
        }
    }
    Err(CallError::Trouble(
        "Someone kept changing the event on Google Calendar while Ore changed its guests.".to_owned(),
    ))
}

/// Ends the series `series` before its instance at `at`, as the call's copy of it ends, deletes
/// its instances changed on their own from there on, and makes `following` in their place. Each is
/// a request of its own, and any may be the last that goes: `following` is made first, so that the
/// series never ends without what goes on from there, and taken back when the series won't end. A
/// series the call deletes, moved since to start no sooner than the split, is deleted whole.
fn split(
    api: &Api,
    call: &Call,
    calendar: &str,
    series: &EventId,
    at: InstanceStart,
    following: Option<&Event>,
) -> Result<Answer, CallError> {
    let master = row(call, series).ok_or(CallError::Gone)?;
    let Series::Recurring(ending) = &master.series else {
        return Err(refused("The event doesn’t repeat any more on Google Calendar."));
    };
    let telling = Telling::guests(call.notify);
    let following = following.map(|following| carry_on(api, calendar, following, call)).transpose()?;
    let ended = if master.status == Status::Cancelled {
        api.delete(calendar, &series.event, telling).map_err(CallError::from).and_then(|reply| match reply {
            Reply::Done(()) | Reply::Gone => Ok(None),
            Reply::Conflict => Err(conflict()),
        })
    } else {
        let ended = api.patch(calendar, &series.event, &body::recurrence(&ending.lines), telling, None);
        ended.map_err(CallError::from).and_then(changed).map(Some)
    };
    let ended = match ended {
        Err(error @ (CallError::Gone | CallError::Server(ServerError::Refused(_)))) => {
            if let Some(following) = &following {
                api.delete(calendar, &following.id, telling)?;
            }
            return Err(error);
        }
        ended => ended?,
    };
    let Some(ended) = ended else {
        return answer(series.calendar, following.into_iter().collect(), vec![series.clone()]);
    };
    let mut removed = Vec::new();
    let later = call.rows.iter().filter(|row| {
        row.series_remote() == Some(series.event.as_str())
            && row.series.instance_start().is_some_and(|start| start >= at)
            && !row.remote.is_empty()
    });
    for instance in later {
        match api.delete(calendar, &instance.remote, telling)? {
            Reply::Done(()) | Reply::Gone => removed.push(instance.id()),
            Reply::Conflict => return Err(conflict()),
        }
    }
    answer(series.calendar, std::iter::once(ended).chain(following).collect(), removed)
}

/// Makes `following`, what a series split goes on as: again when it was made before and taken back,
/// or deleted elsewhere since, as the series still goes on in its place.
fn carry_on(api: &Api, calendar: &str, following: &Event, call: &Call) -> Result<resources::Event, CallError> {
    match make(api, calendar, following, call) {
        Err(CallError::Gone) => {
            let telling = Telling::guests(call.notify);
            changed(api.patch(calendar, &following.remote, &body::event(following), telling, None)?)
        }
        made => made,
    }
}

/// The event an edit left; gone when there was none, or only what is kept of one deleted.
fn changed(reply: Reply<resources::Event>) -> Result<resources::Event, CallError> {
    match reply {
        Reply::Done(event) if is_cancelled(&event) => Err(CallError::Gone),
        Reply::Done(event) => Ok(event),
        Reply::Gone => Err(CallError::Gone),
        Reply::Conflict => Err(conflict()),
    }
}

fn is_cancelled(event: &resources::Event) -> bool {
    event.status == "cancelled"
}

/// Google Calendar's copies of `events`, on the calendar `calendar` is here, and the rows it
/// deleted.
fn answer(calendar: CalendarId, events: Vec<resources::Event>, removed: Vec<EventId>) -> Result<Answer, CallError> {
    let mut answer = Answer { removed, ..Answer::default() };
    for event in events {
        match mapping::event(calendar, event)? {
            Mapped::Event(event) => answer.events.push(*event),
            Mapped::Removed(id) => answer.removed.push(id),
        }
    }
    Ok(answer)
}

fn refused(why: &str) -> CallError {
    CallError::Server(ServerError::Refused(why.to_owned()))
}

/// A change Google Calendar turned down as made over a version it no longer has, which a later
/// try makes over the version it has then.
fn conflict() -> CallError {
    CallError::Trouble("Google Calendar had a newer version of the event than the change was made on.".to_owned())
}

#[cfg(test)]
mod tests;
