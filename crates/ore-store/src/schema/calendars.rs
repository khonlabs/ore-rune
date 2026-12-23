//! The step for the calendars, which are kept apart from the mail.

/// Each account's calendars and their events, as their services last gave them, and the changes
/// made here on their way to those services (ore_calendar::store). What only follows from these,
/// each calendar and event as shown, is worked out again on load. A record's parts the database
/// never looks into are one JSON column (calendar/json.rs); its keys, and what a key or a cascade
/// needs, are columns of their own. A calendar account is the mail account of the same id, but
/// kept apart from it: calendars read again from their services when what is kept of them can't
/// be read, without the mail.
pub(super) const V13: &str = "
-- What is kept of an account beside its calendars (ore_calendar::store::CalendarAccount).
CREATE TABLE calendar_account (
    account INTEGER PRIMARY KEY,
    -- Its colours (ore_calendar::calendar::Palette), as JSON.
    palette TEXT NOT NULL,
    default_event_minutes INTEGER NOT NULL,
    reminds_answered_only INTEGER NOT NULL,
    adds_calls INTEGER NOT NULL,
    -- The kinds of event its service refused to make, as a list (codec::list).
    unsupported TEXT NOT NULL,
    -- Where the next read of its calendar list starts; NULL to read it whole.
    list_token TEXT
) STRICT;

-- Each calendar in an account's list (ore_calendar::calendar::Calendar), and how far its events
-- have been read: 'unread', 'glimpsed', 'read' (on from `listing_token`) or 'rereading' (whole,
-- from `listing_since` on, in microseconds).
CREATE TABLE calendar (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL,
    -- All of it but its id and account, as JSON.
    body TEXT NOT NULL,
    listing TEXT NOT NULL,
    listing_token TEXT,
    listing_since INTEGER
) STRICT;

-- Each event row as its service last gave it (ore_calendar::event::Event), by its id there: a
-- single event or a series under its own, an instance of a series under the series' and where the
-- instance begins by the series' rule ('day:<date>' or 'at:<moment>'), '' for none.
CREATE TABLE calendar_event (
    calendar INTEGER NOT NULL REFERENCES calendar (id) ON DELETE CASCADE,
    event TEXT NOT NULL,
    instance TEXT NOT NULL,
    -- All of the row, as JSON.
    body TEXT NOT NULL,
    PRIMARY KEY (calendar, event, instance)
) STRICT, WITHOUT ROWID;

-- Each change on its way to a calendar's service (ore_calendar::request::Request): 'due' from `at`
-- on, 'asked' at `at`, or 'failed' for `reason`; asked `asked` times, `troubles` of them in vain.
CREATE TABLE calendar_request (
    id INTEGER PRIMARY KEY,
    calendar INTEGER NOT NULL REFERENCES calendar (id) ON DELETE CASCADE,
    -- What it does (ore_calendar::request::Work), as JSON.
    work TEXT NOT NULL,
    notify INTEGER NOT NULL,
    reached INTEGER NOT NULL,
    stage TEXT NOT NULL,
    at INTEGER,
    asked INTEGER NOT NULL,
    troubles INTEGER NOT NULL,
    reason TEXT
) STRICT;
CREATE INDEX calendar_request_calendar ON calendar_request (calendar);
";
