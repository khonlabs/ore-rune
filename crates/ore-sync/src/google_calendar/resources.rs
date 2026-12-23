//! Google Calendar's resources as its API writes them (`calendar/v3`), as far as Ore reads them.
//! Every field may be missing: a calendar shared for free/busy only gives little more than times.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::IgnoredAny;

/// A page of the account's calendar list (`calendarList.list`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct CalendarListPage {
    pub items: Vec<CalendarListEntry>,
    pub next_page_token: Option<String>,
    pub next_sync_token: Option<String>,
}

/// A calendar in the account's list, with the account's own settings for it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct CalendarListEntry {
    pub id: String,
    pub summary: String,
    pub summary_override: Option<String>,
    pub description: Option<String>,
    pub time_zone: Option<String>,
    pub background_color: Option<String>,
    pub foreground_color: Option<String>,
    /// `freeBusyReader`, `reader`, `writerWithoutPrivateAccess`, `writer` or `owner`.
    pub access_role: String,
    pub primary: bool,
    pub selected: bool,
    pub hidden: bool,
    /// Taken out of the list: only a read of what changed says so.
    pub deleted: bool,
    pub default_reminders: Vec<Reminder>,
    pub conference_properties: ConferenceProperties,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct ConferenceProperties {
    pub allowed_conference_solution_types: Vec<String>,
}

/// Google Calendar's colours for calendars and events, by its ids for them (`colors.get`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Colors {
    pub calendar: BTreeMap<String, Color>,
    pub event: BTreeMap<String, Color>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Color {
    pub background: String,
    pub foreground: String,
}

/// A page of the account's settings (`settings.list`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct SettingsPage {
    pub items: Vec<Setting>,
    pub next_page_token: Option<String>,
}

/// One setting: its id and its value, written as text whatever it is.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Setting {
    pub id: String,
    pub value: String,
}

/// A page of a calendar's events (`events.list`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct EventsPage {
    pub items: Vec<Event>,
    pub next_page_token: Option<String>,
    pub next_sync_token: Option<String>,
}

/// One event: a single event, a series (with `recurrence`), or an instance of a series changed or
/// cancelled on its own (with `recurring_event_id` and `original_start_time`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Event {
    pub id: String,
    pub etag: Option<String>,
    /// `confirmed`, `tentative` or `cancelled`.
    pub status: String,
    #[serde(rename = "iCalUID")]
    pub ical_uid: Option<String>,
    pub html_link: Option<String>,
    pub updated: Option<String>,
    pub summary: String,
    pub description: String,
    pub location: String,
    pub color_id: Option<String>,
    pub creator: Option<Person>,
    pub organizer: Option<Person>,
    pub start: Option<When>,
    pub end: Option<When>,
    pub end_time_unspecified: bool,
    pub recurrence: Vec<String>,
    pub recurring_event_id: Option<String>,
    pub original_start_time: Option<When>,
    /// `opaque` (busy) or `transparent` (free).
    pub transparency: Option<String>,
    pub visibility: Option<String>,
    pub attendees: Vec<Attendee>,
    pub attendees_omitted: bool,
    pub guests_can_modify: Option<bool>,
    pub guests_can_invite_others: Option<bool>,
    pub guests_can_see_other_guests: Option<bool>,
    pub private_copy: bool,
    pub locked: bool,
    pub reminders: Option<Reminders>,
    pub conference_data: Option<ConferenceData>,
    pub attachments: Vec<Attachment>,
    pub event_type: Option<String>,
    pub out_of_office_properties: Option<KindProperties>,
    pub focus_time_properties: Option<KindProperties>,
    pub working_location_properties: Option<WorkingLocation>,
}

/// When an event starts or ends: a `date` for whole days, else a `date_time` with the zone it was
/// written in.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct When {
    pub date: Option<String>,
    pub date_time: Option<String>,
    pub time_zone: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Person {
    pub email: Option<String>,
    pub display_name: Option<String>,
    #[serde(rename = "self")]
    pub is_self: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Attendee {
    pub email: String,
    pub display_name: Option<String>,
    /// `needsAction`, `declined`, `tentative` or `accepted`.
    pub response_status: String,
    pub optional: bool,
    pub resource: bool,
    #[serde(rename = "self")]
    pub is_self: bool,
    pub organizer: bool,
    pub comment: Option<String>,
    pub additional_guests: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Reminders {
    pub use_default: bool,
    pub overrides: Vec<Reminder>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Reminder {
    /// `popup` or `email`.
    pub method: String,
    pub minutes: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct ConferenceData {
    pub create_request: Option<CreateRequest>,
    pub entry_points: Vec<EntryPoint>,
    pub conference_solution: Option<ConferenceSolution>,
    pub conference_id: Option<String>,
    pub notes: Option<String>,
}

/// A call asked for, and whether it has been made.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct CreateRequest {
    pub request_id: Option<String>,
    pub conference_solution_key: Option<SolutionKey>,
    pub status: Option<CreateStatus>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct CreateStatus {
    /// `pending`, `success` or `failure`.
    pub status_code: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct SolutionKey {
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct ConferenceSolution {
    pub key: Option<SolutionKey>,
    pub name: Option<String>,
    pub icon_uri: Option<String>,
}

/// One way into a call. Which code it takes depends on the kind of call.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct EntryPoint {
    /// `video`, `phone`, `sip` or `more`.
    pub entry_point_type: String,
    pub uri: String,
    pub label: Option<String>,
    pub pin: Option<String>,
    pub passcode: Option<String>,
    pub access_code: Option<String>,
    pub password: Option<String>,
    pub meeting_code: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Attachment {
    pub file_url: String,
    pub title: String,
    pub mime_type: Option<String>,
    pub icon_link: Option<String>,
}

/// What an out-of-office or focus-time event does besides taking the time.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct KindProperties {
    /// `declineNone`, `declineAllConflictingInvitations` or `declineOnlyNewConflictingInvitations`.
    pub auto_decline_mode: Option<String>,
    pub decline_message: Option<String>,
    /// Focus time only: `available` or `doNotDisturb`.
    pub chat_status: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct WorkingLocation {
    /// `homeOffice`, `officeLocation` or `customLocation`.
    #[serde(rename = "type")]
    pub kind: String,
    pub office_location: Option<Labelled>,
    pub custom_location: Option<Labelled>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Labelled {
    pub label: Option<String>,
}

/// When the calendars asked about are busy (`freebusy.query`), by the ids they were asked by.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct FreeBusy {
    pub calendars: BTreeMap<String, CalendarBusy>,
}

/// One calendar's busy times, or why Google Calendar won't give them: `notFound` for one it has
/// none of by that id, or none the account may see.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct CalendarBusy {
    pub busy: Vec<TimePeriod>,
    pub errors: Vec<IgnoredAny>,
}

/// From `start` up to `end`, as RFC 3339 moments.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct TimePeriod {
    pub start: String,
    pub end: String,
}
