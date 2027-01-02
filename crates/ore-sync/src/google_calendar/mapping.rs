//! Google Calendar's resources in the calendar's terms. An event is a single event, a series (its
//! `recurrence`), or an instance of a series changed or cancelled on its own (its
//! `recurringEventId`, where its series put it at `originalStartTime`). A single event or a series
//! cancelled is gone; an instance cancelled stays, to keep its series from making it, and may say
//! no more than where its series put it. One that says not even that is gone as well: its series
//! no longer makes it, or was moved to another calendar.
//!
//! What an event can't be without (its time, where an instance belongs) is garbled when Google
//! Calendar doesn't say it in a way Ore reads. A value of a field Ore doesn't know is that field's
//! default: Google Calendar may add kinds of values Ore has no word for yet.

use std::sync::Arc;

use ore_calendar::busy::{BusyTimes, FreeBusy};
use ore_calendar::event::{
    Attachment, AutoDecline, Availability, ChatStatus, Conference, ConferenceStatus, EntryKind, EntryPoint,
    GuestPermissions, Kind, KindDetails, Reminder, ReminderMethod, Reminders, Visibility, WorkPlace,
};
use ore_calendar::{
    AccessRole, Attendee, Calendar, CalendarId, Event, EventId, EventTime, InstanceStart, Palette, Person, Recurrence,
    Response, Series, Settings, Status, Swatch, Window,
};
use ore_core::{AccountId, ServerError};

use super::resources::{self, CalendarListEntry, Colors, Setting, When};

/// An event Google Calendar listed, in the calendar's terms.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Mapped {
    Event(Box<Event>),
    /// Cancelled: gone. A single event, a whole series with every instance of it, or an instance its
    /// series no longer makes, named by its own id alone.
    Removed(EventId),
}

/// `resource`, an event of the calendar `calendar` is here.
pub(super) fn event(calendar: CalendarId, resource: resources::Event) -> Result<Mapped, ServerError> {
    let status = status(&resource.status);
    // Of an event deleted, Google Calendar promises no more than its id.
    let is_placed = resource.recurring_event_id.is_some() && resource.original_start_time.is_some();
    if status == Status::Cancelled && !is_placed {
        return Ok(Mapped::Removed(EventId { calendar, event: resource.id.into(), instance: None }));
    }
    let series = match (&resource.recurring_event_id, &resource.original_start_time) {
        (Some(series), Some(original)) => {
            Series::Instance { series: series.as_str().into(), start: instance_start(original)? }
        }
        (Some(_), None) => return Err(placeless()),
        (None, _) if resource.recurrence.is_empty() => Series::Single,
        (None, _) => Series::Recurring(recurrence(&resource.recurrence)),
    };
    let time = match (&resource.start, &series) {
        (Some(start), _) => time(start, resource.end.as_ref())?,
        (None, Series::Instance { start: InstanceStart::Day(day), .. }) => EventTime::day(*day),
        (None, Series::Instance { start: InstanceStart::At(at), .. }) => EventTime::timed(*at, *at, None),
        (None, _) => return Err(timeless()),
    };
    let updated = resource.updated.as_deref().map(moment).transpose()?;
    let defaults = GuestPermissions::default();
    let kind = kind(&resource);
    Ok(Mapped::Event(Box::new(Event {
        calendar,
        remote: resource.id.into(),
        uid: resource.ical_uid.filter(|uid| !uid.is_empty()).map(Arc::from),
        etag: resource.etag.map(Arc::from),
        status,
        series,
        time,
        end_unspecified: resource.end_time_unspecified,
        title: resource.summary,
        details: resource.description,
        location: resource.location,
        color: filled(resource.color_id),
        availability: match resource.transparency.as_deref() {
            Some("transparent") => Availability::Free,
            _ => Availability::Busy,
        },
        visibility: match resource.visibility.as_deref() {
            Some("public") => Visibility::Public,
            Some("private") => Visibility::Private,
            Some("confidential") => Visibility::Confidential,
            _ => Visibility::Default,
        },
        kind,
        organizer: resource.organizer.map(person),
        creator: resource.creator.map(person),
        attendees: resource.attendees.into_iter().filter(|guest| !guest.email.is_empty()).map(attendee).collect(),
        attendees_omitted: resource.attendees_omitted,
        guest_permissions: GuestPermissions {
            can_modify: resource.guests_can_modify.unwrap_or(defaults.can_modify),
            can_invite_others: resource.guests_can_invite_others.unwrap_or(defaults.can_invite_others),
            can_see_other_guests: resource.guests_can_see_other_guests.unwrap_or(defaults.can_see_other_guests),
        },
        private_copy: resource.private_copy,
        locked: resource.locked,
        reminders: match resource.reminders {
            Some(reminders) if !reminders.use_default => {
                Reminders::Own(reminders.overrides.iter().filter_map(reminder).take(Reminders::MOST).collect())
            }
            _ => Reminders::CalendarDefault,
        },
        conference: resource.conference_data.map(conference).map(Box::new),
        attachments: resource.attachments.into_iter().filter_map(attachment).collect(),
        link: filled(resource.html_link),
        updated,
    })))
}

/// A calendar in the account's list. Its id and account are the store's to give.
pub(super) fn calendar(entry: CalendarListEntry) -> Calendar {
    Calendar {
        id: CalendarId::default(),
        account: AccountId::default(),
        remote: entry.id,
        summary: entry.summary,
        summary_override: entry.summary_override.filter(|name| !name.trim().is_empty()),
        details: filled(entry.description),
        zone: filled(entry.time_zone),
        background: filled(entry.background_color),
        foreground: filled(entry.foreground_color),
        access: match entry.access_role.as_str() {
            "owner" => AccessRole::Owner,
            "writer" => AccessRole::Writer,
            "writerWithoutPrivateAccess" => AccessRole::WriterWithoutPrivate,
            "reader" => AccessRole::Reader,
            "freeBusyReader" => AccessRole::FreeBusyReader,
            _ => AccessRole::None,
        },
        primary: entry.primary,
        selected: entry.selected,
        hidden: entry.hidden,
        default_reminders: entry.default_reminders.iter().filter_map(reminder).collect(),
        conference_types: entry.conference_properties.allowed_conference_solution_types,
    }
}

pub(super) fn palette(colors: Colors) -> Palette {
    let swatches = |colors: std::collections::BTreeMap<String, resources::Color>| {
        colors
            .into_iter()
            .map(|(id, color)| (id, Swatch { background: color.background, foreground: color.foreground }))
            .collect()
    };
    Palette { events: swatches(colors.event), calendars: swatches(colors.calendar) }
}

/// The account's settings that the calendar follows, from all of them: the defaults for those
/// Google Calendar didn't give.
pub(super) fn settings(items: &[Setting]) -> Settings {
    let mut settings = Settings::default();
    for setting in items {
        match setting.id.as_str() {
            "defaultEventLength" => {
                if let Some(minutes) = setting.value.parse::<u32>().ok().filter(|minutes| *minutes > 0) {
                    settings.default_event_minutes = minutes;
                }
            }
            "remindOnRespondedEventsOnly" => settings.reminds_answered_only = setting.value == "true",
            "autoAddHangouts" => settings.adds_calls = setting.value == "true",
            _ => {}
        }
    }
    settings
}

/// A series' `lines`, as RFC 5545 has them. Google Calendar gives some dates added to a series the name
/// of a rule, `RRULE:DATE;TZID=Asia/Bangkok:20261214T093000`, which nothing else reads
/// (<https://github.com/allenporter/gcal_sync/blob/main/gcal_sync/model.py>).
fn recurrence(lines: &[String]) -> Recurrence {
    let named = |line: &String| match line.strip_prefix("RRULE:DATE;") {
        Some(dates) => format!("RDATE;{dates}"),
        None => line.clone(),
    };
    Recurrence { lines: lines.iter().map(named).collect() }
}

/// When an event starts and ends. Whole days end the day after their last; an end missing, or
/// before the start, is the shortest the event can be: a day, or no time at all.
fn time(start: &When, end: Option<&When>) -> Result<EventTime, ServerError> {
    if let Some(day) = start.date.as_deref() {
        let start = date(day)?;
        let end = end.and_then(|end| end.date.as_deref()).map(date).transpose()?;
        let end = end.filter(|end| *end > start).unwrap_or_else(|| start.tomorrow().unwrap_or(start));
        return Ok(EventTime::AllDay { start, end });
    }
    let at = start.date_time.as_deref().map(moment).transpose()?.ok_or_else(timeless)?;
    let until = end.and_then(|end| end.date_time.as_deref()).map(moment).transpose()?;
    let zone = filled(start.time_zone.clone());
    let end_zone = filled(end.and_then(|end| end.time_zone.clone())).or_else(|| zone.clone());
    Ok(EventTime::Timed { start: at, end: until.unwrap_or(at).max(at), zone, end_zone })
}

/// Where a series put an instance.
fn instance_start(when: &When) -> Result<InstanceStart, ServerError> {
    match (&when.date, &when.date_time) {
        (Some(day), _) => date(day).map(InstanceStart::Day),
        (None, Some(at)) => moment(at).map(InstanceStart::At),
        (None, None) => Err(placeless()),
    }
}

fn date(text: &str) -> Result<jiff::civil::Date, ServerError> {
    text.parse().map_err(|_| garbled("a date"))
}

/// When each of the people `asked` about is busy, as Google Calendar answered, by the id they were
/// asked by. One it gave no times for, or said why it won't, is unknown.
pub(super) fn busy(asked: &[String], answer: &resources::FreeBusy) -> Result<BusyTimes, ServerError> {
    let said =
        |person: &str| answer.calendars.iter().find(|(id, _)| id.eq_ignore_ascii_case(person)).map(|(_, said)| said);
    let times = |said: &resources::CalendarBusy| -> Result<Vec<Window>, ServerError> {
        said.busy.iter().map(|period| Ok(Window::new(moment(&period.start)?, moment(&period.end)?))).collect()
    };
    asked
        .iter()
        .map(|person| {
            let busy = match said(person) {
                Some(said) if said.errors.is_empty() => FreeBusy::Busy(times(said)?),
                _ => FreeBusy::Unknown,
            };
            Ok((person.clone(), busy))
        })
        .collect()
}

fn moment(text: &str) -> Result<jiff::Timestamp, ServerError> {
    text.parse().map_err(|_| garbled("a time"))
}

fn status(status: &str) -> Status {
    match status {
        "tentative" => Status::Tentative,
        "cancelled" => Status::Cancelled,
        _ => Status::Confirmed,
    }
}

fn kind(resource: &resources::Event) -> Kind {
    let details = |properties: Option<&resources::KindProperties>| {
        let Some(properties) = properties else { return KindDetails::default() };
        KindDetails {
            auto_decline: match properties.auto_decline_mode.as_deref() {
                Some("declineAllConflictingInvitations") => AutoDecline::All,
                Some("declineOnlyNewConflictingInvitations") => AutoDecline::NewOnly,
                _ => AutoDecline::None,
            },
            decline_message: filled(properties.decline_message.clone()),
            chat_status: match properties.chat_status.as_deref() {
                Some("available") => Some(ChatStatus::Available),
                Some("doNotDisturb") => Some(ChatStatus::DoNotDisturb),
                _ => None,
            },
        }
    };
    match resource.event_type.as_deref().unwrap_or("default") {
        "default" => Kind::Standard,
        "outOfOffice" => Kind::OutOfOffice(details(resource.out_of_office_properties.as_ref())),
        "focusTime" => Kind::FocusTime(details(resource.focus_time_properties.as_ref())),
        "workingLocation" => {
            let place = resource.working_location_properties.as_ref();
            let label = |labelled: Option<&resources::Labelled>| filled(labelled.and_then(|l| l.label.clone()));
            Kind::WorkingLocation(match place.map(|place| place.kind.as_str()) {
                Some("homeOffice") => WorkPlace::Home,
                Some("officeLocation") => {
                    WorkPlace::Office { label: label(place.and_then(|place| place.office_location.as_ref())) }
                }
                _ => WorkPlace::Elsewhere { label: label(place.and_then(|place| place.custom_location.as_ref())) },
            })
        }
        "birthday" => Kind::Birthday,
        "fromGmail" => Kind::FromMail,
        other => Kind::Other(other.to_owned()),
    }
}

fn person(person: resources::Person) -> Person {
    Person { email: filled(person.email), name: filled(person.display_name), is_self: person.is_self }
}

fn attendee(guest: resources::Attendee) -> Attendee {
    Attendee {
        email: guest.email.into(),
        name: filled(guest.display_name),
        response: match guest.response_status.as_str() {
            "accepted" => Response::Accepted,
            "tentative" => Response::Tentative,
            "declined" => Response::Declined,
            _ => Response::NeedsAction,
        },
        optional: guest.optional,
        resource: guest.resource,
        is_self: guest.is_self,
        organizer: guest.organizer,
        comment: filled(guest.comment),
        additional_guests: guest.additional_guests,
    }
}

/// A reminder by a way Ore knows: a text message, which Google Calendar no longer sends, isn't.
fn reminder(reminder: &resources::Reminder) -> Option<Reminder> {
    let method = match reminder.method.as_str() {
        "popup" => ReminderMethod::Popup,
        "email" => ReminderMethod::Email,
        _ => return None,
    };
    Some(Reminder { method, minutes: reminder.minutes.min(Reminder::LONGEST_MINUTES) })
}

fn conference(data: resources::ConferenceData) -> Conference {
    let request = data.create_request.as_ref();
    let asked = request.and_then(|request| request.status.as_ref()).map(|status| status.status_code.as_str());
    let status = match asked {
        Some("pending") => Some(ConferenceStatus::Pending),
        Some("failure") => Some(ConferenceStatus::Failed),
        Some(_) => Some(ConferenceStatus::Made),
        None => (!data.entry_points.is_empty()).then_some(ConferenceStatus::Made),
    };
    let solution = data.conference_solution.as_ref();
    let solution_type = solution
        .and_then(|solution| solution.key.as_ref())
        .or_else(|| request.and_then(|request| request.conference_solution_key.as_ref()))
        .map(|key| key.kind.clone());
    Conference {
        solution_name: filled(solution.and_then(|solution| solution.name.clone())),
        solution_type: filled(solution_type),
        icon: filled(solution.and_then(|solution| solution.icon_uri.clone())),
        conference_id: filled(data.conference_id),
        status,
        request_id: filled(request.and_then(|request| request.request_id.clone())),
        entry_points: data.entry_points.into_iter().filter(|entry| !entry.uri.is_empty()).map(entry_point).collect(),
        notes: filled(data.notes),
    }
}

fn entry_point(entry: resources::EntryPoint) -> EntryPoint {
    let code =
        [entry.pin, entry.passcode, entry.access_code, entry.password, entry.meeting_code].into_iter().find_map(filled);
    EntryPoint {
        kind: match entry.entry_point_type.as_str() {
            "video" => EntryKind::Video,
            "phone" => EntryKind::Phone,
            "sip" => EntryKind::Sip,
            _ => EntryKind::More,
        },
        uri: entry.uri,
        label: filled(entry.label),
        code,
    }
}

/// A file attached where Google keeps it; one without a link is no file to open.
fn attachment(file: resources::Attachment) -> Option<Attachment> {
    if file.file_url.is_empty() {
        return None;
    }
    let title = if file.title.is_empty() { file.file_url.clone() } else { file.title };
    Some(Attachment { title, link: file.file_url, mime_type: filled(file.mime_type), icon: filled(file.icon_link) })
}

/// `text`, when there is any.
fn filled<T: From<String>>(text: Option<String>) -> Option<T> {
    text.filter(|text| !text.trim().is_empty()).map(T::from)
}

fn garbled(what: &str) -> ServerError {
    ServerError::Garbled(format!("Google Calendar sent {what} Ore couldn’t read."))
}

fn timeless() -> ServerError {
    ServerError::Garbled("Google Calendar sent an event without a time.".to_owned())
}

fn placeless() -> ServerError {
    ServerError::Garbled("Google Calendar sent an instance of a series without where the series puts it.".to_owned())
}

#[cfg(test)]
mod tests;
