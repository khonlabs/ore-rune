//! Find a Time: a sheet over the editor that lays a day of the event's guests side by side, each
//! one's busy times against the hours of the day and the event's own time outlined across them,
//! and suggests the first times everyone is free. Choosing one moves the event there; the sheet
//! stays, to try another day, until Done.
//!
//! The person's own row comes from their calendars here ([`Draft::my_busy`]). The guests' are
//! asked of the account's calendar service for each day shown ([`CalendarHost::find_busy`]), and
//! come back through [`answer`]: until then their rows wait, and an answer about a day the person
//! moved on from is let go. A guest's calendar counts the event's saved time as busy, so that is
//! taken out of theirs. What the sheet shows is the editor's ([`Over::FindingTime`]); [`step`]
//! moves it on.

use std::ops::Range;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::busy::{BusyQuery, BusyTimes, FreeBusy, free_slots};
use ore_calendar::draft::Draft;
use ore_calendar::time::{Window, add_days, instant, start_of};
use ore_core::{AccountId, ServerError};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, Loader};

use super::{Editor, KEY, Over, edit};
use crate::{CalendarHost, look, when};

/// How wide the sheet is: a day's hours with room for each one's label.
const WIDTH: f32 = 80.0 * space::GRID;
/// How wide the names are, beside each one's day.
const NAME_WIDTH: f32 = 17.0 * space::GRID;
/// How tall a day's bar is.
const BAR: f32 = 3.0 * space::GRID;
/// How tall the space for the times suggested is, whatever it holds, so the sheet doesn't grow and
/// shrink from one day to the next.
const SUGGESTIONS_HEIGHT: f32 = 8.0 * space::GRID;
/// The most times suggested at once.
const SUGGESTED: usize = 4;
/// The most hours labelled along the top: past it, every other one, or every third.
const LABELLED_HOURS: usize = 12;
/// How strongly busy time is filled, and how strongly the stripes of a day that can't be seen
/// show.
const BUSY_FILL: f32 = 0.55;
const UNSEEN_STRIPES: f32 = 0.35;

/// The sheet's key, `calendar-editor-find`; its parts are keyed under it
/// (`calendar-editor-find-next`).
pub(super) fn key(part: &str) -> String {
    match part {
        "" => format!("{KEY}-find"),
        part => format!("{KEY}-find-{part}"),
    }
}

/// Find a Time, as the editor lays it over the window: the day it shows, and what the guests'
/// calendar service said about it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct FindingTime {
    /// The account whose calendar service is asked: that of the event's calendar.
    account: AccountId,
    day: Date,
    guests: Guests,
}

/// What the calendar service said about the guests' day.
#[derive(Debug, PartialEq, Eq)]
enum Guests {
    /// Asked as `query` says: the sheet waits.
    Asking(BusyQuery),
    /// When each guest is busy, by the address they were asked by.
    Known(BusyTimes),
    /// Why it couldn't say, as the sheet puts it.
    Failed(String),
}

/// What happens to the sheet.
#[derive(Debug)]
pub(super) enum Event {
    /// Another day shown, its guests asked about as `query` says.
    Show { day: Date, query: BusyQuery },
    /// What the calendar service came to on `query`.
    Answered { query: BusyQuery, result: Result<BusyTimes, ServerError> },
}

/// What a step asks of the host.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effect {
    None,
    /// Ask `account`'s calendar service `query`, and answer with [`Event::Answered`].
    Ask {
        account: AccountId,
        query: BusyQuery,
    },
}

impl FindingTime {
    /// The sheet on `day`, for `account` to ask `query` about it: with nobody to ask, nobody's day
    /// waits.
    fn showing(account: AccountId, day: Date, query: BusyQuery) -> (Self, Effect) {
        if query.people.is_empty() {
            return (Self { account, day, guests: Guests::Known(BusyTimes::new()) }, Effect::None);
        }
        let guests = Guests::Asking(query.clone());
        (Self { account, day, guests }, Effect::Ask { account, query })
    }

    /// When `guest` is busy, besides the event's saved time `saved`: None while it is asked, or
    /// it couldn't be said; unknown where their calendar service wouldn't say.
    fn busy(&self, guest: &str, saved: Option<Window>) -> Option<FreeBusy> {
        let Guests::Known(times) = &self.guests else { return None };
        let busy = times.get(guest).cloned().unwrap_or(FreeBusy::Unknown);
        Some(saved.map_or_else(|| busy.clone(), |saved| busy.excluding(saved)))
    }
}

/// Moves the sheet on by `event`.
pub(super) fn step(finding: &mut FindingTime, event: Event) -> Effect {
    match event {
        Event::Show { day, query } => {
            let (shown, effect) = FindingTime::showing(finding.account, day, query);
            *finding = shown;
            effect
        }
        Event::Answered { query, result } => {
            if matches!(&finding.guests, Guests::Asking(asked) if *asked == query) {
                finding.guests = match result {
                    Ok(times) => Guests::Known(times),
                    Err(why) => Guests::Failed(format!("Couldn’t read when people are free: {why}")),
                };
            }
            Effect::None
        }
    }
}

/// Does what a step asked.
fn run<H: CalendarHost>(host: &mut H, effect: Effect) {
    if let Effect::Ask { account, query } = effect {
        host.find_busy(account, query);
    }
}

/// The account whose calendar service the editor's Find a Time asks: the event's calendar's,
/// while the event has guests and the person may change its time. None while it can't be opened.
pub(super) fn account_to_ask<H: CalendarHost>(editor: &Editor, host: &H) -> Option<AccountId> {
    let (draft, store) = (&editor.draft, host.calendars());
    if draft.guests().next().is_none() || !draft.permissions(store).edit_details {
        return None;
    }
    draft.calendar(store).map(|calendar| calendar.account)
}

/// Opens the sheet on the event's first day, asking about its guests. False when the editor isn't
/// open on an event it can be opened for ([`account_to_ask`]).
pub(crate) fn open<H: CalendarHost>(host: &mut H) -> bool {
    let mut opened = None;
    edit(host, |editor, host| {
        let Some(account) = account_to_ask(editor, host) else { return };
        let zone = host.calendar_half().zone();
        let day = editor.draft.starts(zone).date();
        let (finding, effect) = FindingTime::showing(account, day, editor.draft.busy_query(day, zone));
        editor.over = Over::FindingTime(finding);
        opened = Some(effect);
    });
    let Some(effect) = opened else { return false };
    run(host, effect);
    true
}

/// Shows the day `days` from the one shown, asking about it.
fn show_day<H: CalendarHost>(host: &mut H, days: i32) {
    let mut effect = Effect::None;
    edit(host, |editor, host| {
        let Over::FindingTime(finding) = &mut editor.over else { return };
        let zone = host.calendar_half().zone();
        let day = add_days(finding.day, days);
        effect = step(finding, Event::Show { day, query: editor.draft.busy_query(day, zone) });
    });
    run(host, effect);
}

/// Takes in what `account`'s calendar service came to on `query`.
pub(crate) fn answer<H: CalendarHost>(
    host: &mut H,
    account: AccountId,
    query: BusyQuery,
    result: Result<BusyTimes, ServerError>,
) {
    edit(host, |editor, _| {
        if let Over::FindingTime(finding) = &mut editor.over
            && finding.account == account
        {
            step(finding, Event::Answered { query, result });
        }
    });
}

/// Moves the event to `slot`, a time everyone is free.
fn choose<H: CalendarHost>(host: &mut H, slot: Window) {
    edit(host, |editor, host| {
        let zone = host.calendar_half().zone().clone();
        editor.change(&zone, |draft| draft.move_to(slot, &zone));
    });
}

/// Closes the sheet, the event at the time last chosen.
fn done<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, _| {
        if matches!(editor.over, Over::FindingTime(_)) {
            editor.over = Over::Nothing;
        }
    });
}

/// The button under the guests that opens the sheet.
pub(super) fn button<H: CalendarHost>(k: &Kit) -> El {
    let button = Button::new("Find a Time")
        .icon(&icons::GUESTS)
        .control_size(ControlSize::Regular)
        .variant(ButtonVariant::Neutral)
        .on_press(|host: &mut H| {
            open(host);
        })
        .build(k)
        .key(key("button"));
    row().child(button)
}

/// One row of the sheet: whose day it is, and when they are busy; None while it isn't known.
struct Person {
    key: String,
    name: String,
    busy: Option<FreeBusy>,
}

/// The sheet over the window in `layer`, while `editor` has it open.
pub(super) fn view<H: CalendarHost>(host: &H, editor: &Editor, scheme: &Scheme, layer: &mut Vec<El>) {
    let Over::FindingTime(finding) = &editor.over else { return };
    let k = &scheme.kit;
    let half = host.calendar_half();
    let (zone, draft) = (half.zone(), &editor.draft);
    let working = working_hours(host);
    let hours = draft.hours_on(finding.day, working.clone(), zone);
    let span = Window::new(at_hour(finding.day, hours.start, zone), at_hour(finding.day, hours.end, zone));
    let saved = draft.saved_window(zone);
    let mine = draft.my_busy(host.calendars(), Window::days(finding.day, finding.day, zone), zone);
    let mut people = vec![Person { key: key("you"), name: "You".to_owned(), busy: Some(mine) }];
    people.extend(draft.guests_to_ask().map(|guest| Person {
        key: key(&format!("guest-{}", guest.email)),
        name: guest.display_name().to_owned(),
        busy: finding.busy(&guest.email, saved),
    }));
    let event = draft.event().time.window(zone);
    // More people than the window has room for scroll, the hours over them and the times suggested
    // under them staying in sight.
    let rows = fitted(space::SM)
        .key(key("people"))
        .scroll(ScrollSpec::default())
        .children(people.iter().map(|person| person_row(k, person, event, span, zone)));
    let days = fitted(space::SM).child(day_stepper::<H>(finding.day, k)).child(hour_scale(k, hours)).child(rows);
    let suggestions = suggestions::<H>(host, draft, finding, &people, working, k);
    let body = fitted(space::MD)
        .child(days)
        .child(col().key(key("suggestions")).w_full().min_h(SUGGESTIONS_HEIGHT).child(suggestions));
    Dialog::new(key(""), "Find a Time")
        .width(WIDTH)
        .child(widgets::dialog_body(k, body))
        .footer(footer::<H>(k))
        .fit()
        .open(true)
        .on_close(done::<H>)
        .build(k, layer);
}

/// A column as tall as what is in it, or as there is room for.
fn fitted(gap: f32) -> El {
    col().w_full().min_h(0.0).shrink().gap(gap)
}

/// The person's working hours, where times are suggested.
fn working_hours<H: CalendarHost>(host: &H) -> Range<i8> {
    let working = host.calendar_choices().working_hours;
    to_hour(working.start())..to_hour(working.end())
}

/// An hour of the day, 0 to 24, as the domain counts them.
fn to_hour(hour: u8) -> i8 {
    i8::try_from(hour).unwrap_or(24)
}

/// The moment `hour` starts on `day` in `zone`; 24 is the midnight that ends it.
fn at_hour(day: Date, hour: i8, zone: &TimeZone) -> Timestamp {
    if hour >= 24 { start_of(add_days(day, 1), zone) } else { instant(day.at(hour.max(0), 0, 0, 0), zone) }
}

/// The day shown, and a step to either side of it.
fn day_stepper<H: CalendarHost>(day: Date, k: &Kit) -> El {
    let step_button = |icon, label: &str, part: &str, days: i32| {
        IconButton::new(icon)
            .variant(IconButtonVariant::GhostMuted)
            .label(label)
            .help(label)
            .on_press(move |host: &mut H| show_day(host, days))
            .build(k)
            .key(key(part))
    };
    row()
        .gap(space::XS)
        .center_y()
        .child(step_button(&icons::PREVIOUS, "Previous Day", "previous", -1))
        .child(
            text(when::weekday_and_date(day))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .key(key("day"))
                .min_w(NAME_WIDTH - 2.0 * BAR),
        )
        .child(step_button(&icons::NEXT, "Next Day", "next", 1))
}

/// The hours along the top, each over the start of its part of the bars; past a dozen, only some.
fn hour_scale(k: &Kit, hours: Range<i8>) -> El {
    let count = hours.len().max(1);
    let every = count.div_ceil(LABELLED_HOURS);
    let cells = hours.enumerate().map(|(place, hour)| {
        let label = (place % every == 0)
            .then(|| text(when::hour(u8::try_from(hour).unwrap_or(0))).font(k.ty.small).color(k.c.text_muted));
        el().w_frac(1.0 / count as f32).children(label)
    });
    row().w_full().a11y_hidden().child(el().w(NAME_WIDTH)).child(row().grow(1.0).min_w(0.0).children(cells))
}

/// A person's name, and their day across `span`.
fn person_row(k: &Kit, person: &Person, event: Window, span: Window, zone: &TimeZone) -> El {
    let name = text(person.name.clone()).font(k.ty.ui).color(k.c.text_base).truncate();
    let label = format!("{}: {}", person.name, busy_words(person.busy.as_ref(), zone));
    row()
        .key(person.key.clone())
        .w_full()
        .center_y()
        .child(row().w(NAME_WIDTH).pr(space::SM).child(name))
        .child(bar(k, person.busy.as_ref(), event, span).label(label).key(format!("{}-day", person.key)))
}

/// A day across `span`: the busy times filled, striped while it can't be seen, empty while it
/// waits; the event's own time outlined over it.
fn bar(k: &Kit, busy: Option<&FreeBusy>, event: Window, span: Window) -> El {
    let shape = |el: El| el.h_full().radius(k.radius.xs);
    let mut track = el()
        .grow(1.0)
        .min_w(0.0)
        .h(BAR)
        .radius(k.radius.xs)
        .fill(k.c.surface_base)
        .border(1.0, k.c.border_weak)
        .role("img");
    match busy {
        Some(FreeBusy::Busy(times)) => {
            let fill = k.c.bg_accent.alpha(BUSY_FILL);
            track = track.children(times.iter().filter_map(|time| placed(span, *time, shape(el()).fill(fill))));
        }
        Some(FreeBusy::Unknown) => {
            track =
                look::striped(track, k.c.text_muted.alpha(UNSEEN_STRIPES)).help("Their calendar isn’t shared with you");
        }
        None => {}
    }
    track.children(placed(span, event, shape(el()).min_w(2.0).border(2.0, k.c.text_base)))
}

/// `inner` across the part of `span` that `time` takes; None when it takes none of it.
fn placed(span: Window, time: Window, inner: El) -> Option<El> {
    if !span.touches(time.start, time.end) {
        return None;
    }
    let length = span.duration().as_secs_f64().max(1.0);
    let at = |moment: Timestamp| moment.clamp(span.start, span.end).duration_since(span.start).as_secs_f64() / length;
    let (from, to) = (at(time.start), at(time.end));
    Some(
        row()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(el().w_frac(from as f32))
            .child(inner.w_frac((to - from) as f32)),
    )
}

/// A day in words, for assistive technology.
fn busy_words(busy: Option<&FreeBusy>, zone: &TimeZone) -> String {
    match busy {
        None => "not known yet".to_owned(),
        Some(FreeBusy::Unknown) => "not shared".to_owned(),
        Some(FreeBusy::Busy(times)) if times.is_empty() => "free all day".to_owned(),
        Some(FreeBusy::Busy(times)) => {
            let times: Vec<String> = times.iter().map(|time| slot_words(*time, zone)).collect();
            format!("busy {}", times.join(", "))
        }
    }
}

/// `09:00 – 10:30`.
fn slot_words(slot: Window, zone: &TimeZone) -> String {
    format!("{} – {}", when::time(slot.start, zone), when::time(slot.end, zone))
}

/// The first times everyone whose day can be seen is free within the working hours, once the
/// calendar service has answered: none before now on today; each moves the event there.
fn suggestions<H: CalendarHost>(
    host: &H,
    draft: &Draft,
    finding: &FindingTime,
    people: &[Person],
    working: Range<i8>,
    k: &Kit,
) -> El {
    match &finding.guests {
        Guests::Asking(_) => {
            return row().key(key("asking")).center_y().child(Loader::new().size(14.0).build(k));
        }
        Guests::Failed(why) => {
            return text(why.clone())
                .font(k.ty.ui)
                .color(k.c.warning.fg)
                .wrap()
                .w_full()
                .role("alert")
                .key(key("failed"));
        }
        Guests::Known(_) => {}
    }
    let half = host.calendar_half();
    let zone = half.zone();
    let today = half.now().to_zoned(zone.clone()).date();
    let busy: Vec<FreeBusy> = people.iter().filter_map(|person| person.busy.clone()).collect();
    let length = draft.length_to_find(host.calendars());
    let after = (finding.day <= today).then(|| half.now());
    let slots = free_slots(&busy, finding.day, working, length, zone, SUGGESTED, after);
    let heading = match slots.is_empty() {
        true if finding.day < today => "This day has passed.",
        true => "No time everyone is free in these hours.",
        false => who_is_free(people),
    };
    let pills = slots.into_iter().map(|slot| {
        let chosen = draft.is_at(slot);
        Button::new(slot_words(slot, zone))
            .control_size(ControlSize::Regular)
            .variant(if chosen { ButtonVariant::Submit } else { ButtonVariant::Outline })
            .pressed(chosen)
            .on_press(move |host: &mut H| choose(host, slot))
            .build(k)
            .key(key(&format!("slot-{}", slot.start.as_second())))
    });
    col()
        .w_full()
        .gap(space::XS)
        .child(text(heading).font(k.ty.small_medium).color(k.c.text_muted).role("heading").level(3))
        .child(row().gap(space::XS).children(pills))
}

/// Who is free at the times suggested among `people`, the person first: a guest whose calendar
/// isn't shared may be busy at any of them.
fn who_is_free(people: &[Person]) -> &'static str {
    let unseen = people.iter().filter(|person| matches!(person.busy, Some(FreeBusy::Unknown))).count();
    match unseen {
        0 => "Everyone is free",
        _ if unseen + 1 == people.len() => "You are free",
        _ => "Everyone whose calendar you can see is free",
    }
}

/// What the sheet can show, then Done.
fn footer<H: CalendarHost>(k: &Kit) -> El {
    let about =
        text("Times show as busy only for calendars shared with you.").font(k.ty.caption()).color(k.c.text_muted);
    let done = Button::new("Done")
        .variant(ButtonVariant::Submit)
        .on_press(done::<H>)
        .build(k)
        .key(key("done"))
        .default_button();
    row().w_full().gap(space::SM).center_y().child(about).child(el().grow(1.0)).child(done)
}

#[cfg(test)]
mod tests;
